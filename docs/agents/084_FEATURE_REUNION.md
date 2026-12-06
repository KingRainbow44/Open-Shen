# Human - Stellar Reunion

Task b23: build these catalogue features (read each one's catalogue entry, blockers and the plan
docs it points to first):
- FUT-13	Stellar Reunion as 7.2 has it: eligibility, sign-in, missions and their watchers, privileges such as the resin	|| client recovery (the 7.2 Stellar Reunion messages and client logic)

Scope: FUT-13 Stellar Reunion as 7.2 has it (eligibility, sign-in, missions and their watchers,
privileges such as the resin bonus). Recover the 7.2 messages and client logic statically from the
maintainer-supplied 7.2 version dump and the protocol repo's v72 scripts; official 3.4 has the
older Reunion (read it for the server side). You MAY change the protocol repository (fetch and
rebase on origin/main first; take the first free base id after the highest on origin/main; retry
on conflict). Document every guess; keep `client recovery` on the in-game checks it affects.

---

# Agent - Stellar Reunion

## Scope

FUT-13, the returnee event: a player away long enough gets a 14-day Stellar Reunion with a daily
sign-in, mission watchers that pay rewards and score, score breakpoints, and a daily-limited
privilege that doubles Original Resin claims at domains and ley line blossoms. Server logic is
official 3.4's `PlayerReunionComp` and `Reunion`; crate `open-shen-feature-reunion`.

Sources, strongest first: official 3.4 (the whole server side), the 7.2 client tables in the live
pack, the maintainer-supplied 7.2 version dump (the 7.2 message shapes), the protocol repo's v72
mapping, the Fandom wiki "Stellar Reunion" page (what 7.2 players see).

## What 7.2 has

### Tables

The 7.2 client ships two table sets:

- The 3.4 set, all columns named except the privilege's daily count: `ReunionSchedule` (one row,
  1005: level 10, sign-in group 5, mission 3, privilege 1, first gift 3006300; official 3.4's
  row 1005 has sign-in group 3 and mission 5, see "Pack row fix"), `ReunionSignIn`
  (five groups of seven days), `ReunionMission` (six, score breakpoints 100, 200, 400),
  `ReunionWatcher` (groups 1001 to 1005, level ranges, score, unlock day),
  `ReunionPrivilege` (one row: dungeon `DUNGEON_DAILY_FIGHT`, blossom
  `BLOSSOM_REFRESH_SCOIN;BLOSSOM_REFRESH_EXP`, 21 in all, `FCCFLHEPDOE` 3 a day).
- A V2 set with most columns obfuscated: `ReunionV2Schedule` (one row), `ReunionV2SignIn` (two
  groups of seven), `ReunionV2Privilege` (two rows, a third kind
  `REUNION_V2_PRIVILEGE_TYPE_PERSONALLINE_OR_COOP` of 3: the key-free hangouts),
  `ReunionV2Watcher` (typed `AREA`, `QUEST` and the rest, each with its own reward),
  `ReunionV2WPWatcher` and `ReunionV2WPReward` (the "Reunion Gifts" EXP tasks and the 250 to
  1000 breakpoints), `ReunionV2Area`, `ReunionV2Quest`, `ReunionV2Role`, `ReunionV2Beyond`,
  `ReunionV2Video` and `ReunionV2VideoReward`.

The wiki's 7.2 page matches the V2 set (21 double drops at 3 a day, the gifts' 250/500/750/1000
EXP, locales, the Homeward Path quests, the video). The 7.2 client keeps a page for each set
(client recovery, 12-06-2026, static). The main page's reunion button opens the V2 page
(context `DCJLPHAEGGM`, view `MonoReunionV2Page`: Region, Quest, Avatar and Beyond tabs, a
privilege page and the hot spots; its sign-in rows are `MonoReunionV2SignInRewardItem`) as soon
as the main page's generic open check passes (0x14D5C9590, scene and dungeon state, nothing
reunion specific). The 3.4 page (context `INNIBKEKCBI`, view `MonoReunionPage`: sign-in, task,
privilege and guide tabs) opens only from the events overview's reunion entry
(`MonoActivityReunion`, 0x15127B2B0), on its guide tab. So the icon's page reads the V2 set;
which brief fields it needs and how the V2 schedule's obfuscated columns map are still client
recovery, and the V2 set is not wired. This round builds on the 3.4 set (open question 1).

`CONST_VALUE_REUNION_PARAM` is `45, 14, 14`: official `getReunionCDTime` (45 days since the last
activation), `getReunionPlayerLostTime` and `getReunionLastTime` (14 days away, 14 days long).
The wiki gives the same three numbers; the order of the two 14s is assumed.
`CONST_VALUE_REUNION_WP_PARAM` (`30, 45, 60`) is the gifts' level, absence and cooldown (V2).

### Messages

The v72 mapping already carries every 3.4 message the dump names (009). From the dump:

| 7.2 cmd | Message | 7.2 state |
|---|---|---|
| 4610 / 20945 | `ReunionBriefInfoReq` / `Rsp` | mapped |
| 26637 | `ReunionActivateNotify` | mapped; an extra bool at 1 (`KGDCGGDELJM`) unread |
| 26881 | `ReunionDailyRefreshNotify` | mapped |
| 23084 | `ReunionSettleNotify` | mapped |
| 504 | `ReunionPrivilegeChangeNotify` | mapped; an extra uint32 at 14 (`DNJPLFPPAMB`) |
| 5806 / 23256, 22721 / 28810 | sign-in info and claim | mapped |
| 3254 / 2839, 9145 / 23953, 3142 / 26498 | mission info, watcher claim, mission claim | mapped |
| 4989 | `UpdateReunionWatcherNotify` | mapped |
| ? / 29513 | `GetReunionPrivilegeInfoReq` / `Rsp` | rsp mapped; the dump has no req id (AstaPS names 8481), so no handler |
| ? / 26008 | `TakeReunionFirstGiftRewardReq` / `Rsp` | rsp mapped, req id unrecovered |
| ? / 23774 | `TakeReunionVideoRewardRsp` (`LAHGBMAKKOG`) | new: video info at 1, retcode 13 |
| 28556 / 6777 | `TakeReunionGiftsWatcherReq` (`JDGJLPBECOC`): the task's watcher id at 9 (agent reading) | mapped |
| 3350 / 6777 | `TakeReunionGiftsRewardReq` (`CGFFFDFNLFN`): `ReunionV2WPReward` ids at 7 | mapped |
| 6777 | `TakeReunionGiftsRsp` (`PKEFEAJJNDO`), both gifts claims' reply: retcode 10, the gifts info at 6; two uint32 lists (5, 12), not traced | mapped, the lists unmapped and unverified |
| 7964 | `ReunionGiftsNotify` (`POFNEIOFPLI`): the gifts info at 2, replacing the brief's | mapped |
| 6352 / 7064? | `TakeAllReunionSignInRewardReq` (`BHIBKJOLMDO`), the sign-in claim of every claimable day: the days at 5; `TakeAllReunionSignInRewardRsp` (`GDIHMGEDJJM` on 7064: retcode 5, the sign-in info at 11, uint32 lists 9 and 15) is its reply by shape only | mapped, the lists unmapped and unverified |
| ? / 29902 | `OMKKKEIOINF`: `MPOLMKMGLCP` at 9, retcode 5 | new, unnamed |

7.2's `ReunionPrivilegeInfo` is `{4 [] {3, 1, 11 uint32}, 7, 10, 2 uint32}`, all obfuscated;
`NNNGLNKLMOF` sits at 10 there and at 13 in the brief info, where 3.4 has `privilege_id` in both,
so 10 is likely `privilege_id`; 2 and 7 are `cur_day_count` and `total_count` in some order. The
brief info keeps `version` 11, `mission_id` 10, `sign_in_config_id` 2, `start_time` 9,
`finish_time` 8 and adds three bools (5, 6, 14), three uint32 (12, 13, 15), two uint32 lists
(4, 633), the report types (3) and three new messages: the gifts (`FHOEEHMDHGC` at 955: watchers,
`cur_score`, `is_activated` and pair lists), the video (`MJADHNOAHOF` at 910) and an avatar list
with a fixed32 window (`MPOLMKMGLCP` at 7, likely the "Current Wish" banner's characters). None
of the unnamed fields is mapped this round: the server fills the 3.4 names and v72 drops what it
lacks.

## Design

`crates/open-shen-feature-reunion`, plugin `feature-reunion`, burst rank 4500 (official
`PlayerReunionComp`'s index). Off by default: `all-logic` leaves it out until FUT-13's in-game
checks pass, so it is built with the `feature-reunion` cargo feature only.

- `config.rs`: `Rules { cd_days, lost_days, last_days }` from `CONST_VALUE_REUNION_PARAM`;
  `current_schedule` (official `findCurVersionReunionScheduleConfig`: the only row, none when
  there are several); `PrivilegeKind { Dungeon, Blossom }` with the table names;
  `level_in_range` (official `isLevelInWatcherLevelRange`); `watcher_set` (a group's live rows
  in the player's level range).
- `record.rs`: the `Reunion` component, `last_activate` plus `Option<Active>`, and the pure
  official steps: `eligible`, `Active::start`, `is_finished`, `auto_sign_in`,
  `refresh_privilege`, `remaining_privilege`, `privilege_matches`, `use_privilege`,
  `open_day_start` (official `getBeginTimeByOpenDay`), `sign_in_rewards`, `watcher_claim` and
  `take_watcher`, `mission_reward` and `take_mission_reward`, `has_sign_in_reward`,
  `has_mission_reward`, `watcher_finished`.
- `handlers.rs`: the login hook. A fresh or transfer login deactivates a finished reunion, tries
  to activate one, re-adds the mission watchers, signs in, refreshes the privilege and starts the
  settle timer. A relogin (official `isRelogin`, read through `ReunionReads`) does none of that
  and only owes the activate notify. The login path drops what its hooks send, so the hook
  records the owed `ReunionSettleNotify` and `ReunionActivateNotify` and the burst sends them
  (official `sendReunionActivateNotify`: empty unless one is activated). Also the daily refresh
  (`ReunionDailyRefreshNotify`), the settle timer (armed again when a clock set back makes it
  fire early), `WatcherProgressed` for `Reunion` watchers (`UpdateReunionWatcherNotify`), and
  six request handlers, three more for the gifts and the sign-in ("Reunion Gifts claims"). A
  step that changes nothing is not written back, so the save stays clean.
- `config.rs` also has `v2_watcher_set`: the V2 schedule's watcher group (see "V2 watchers"),
  and `GiftRules`, `gift_watcher_set`, `gift_target`, `v2_watcher_type_code` and
  `gift_finish_code` (see "Reunion Gifts"); `record.rs` has `gifts_eligible` and `Active::v2_finish_report`.
- `persist.rs`: the `feature-reunion/reunion` save part, official `PlayerReunionCompBin` fields.
- `lib.rs`: `ReunionReads`, and `privilege_valid` and `use_privilege` for the game seam.
  World crates may not call a feature crate, so world-gadget holds a `ReunionPrivilegeRead`
  (`PrivilegeClaim::Dungeon` with the dungeon's type, `Blossom` with the chest row's refresh
  type) that the seam installs; without it every privilege claim is `FAIL`.
- `src/open-shen-game/src/seam/reunion_brief.rs`, built whatever the features: an
  `on_request_fallback` for `ReunionBriefInfoReq`, which the 7.2 client sends on every Paimon menu
  open, answering official's no-reunion reply (`SUCC`, `is_activate` false, no brief). The
  plugin's own handler replaces it whenever `feature-reunion` is registered.
- `src/open-shen-game/src/seam/reunion.rs`: installs `ReunionReads` (`LoginInfo`'s `Relogin`)
  and the privilege read; `interact.rs` spends a privilege claim's use with `use_privilege`
  after the grant's item notifies (official `addPrivilegeCount` after `addItemBatch`).

Unit tests cover `record.rs` and `config.rs` (eligibility, sign-in, claims, privilege counts,
open days, level ranges), the save part and the burst rank. Handlers and notifies are in-game
checks.

Deviations, each documented where it lives:

- Official counts the absence from the last logout; Open Shen keeps no logout time, so the
  previous login's start stands in (`LoginTimes::last`). An absence that began with a long
  session counts a day or so long. No persisted logout time exists to tighten it.
- Official's feature switch "closed with mark" is not built (no feature switches).
- `version` is `"7.2"` (official sends its own version string; the 7.2 value is unrecovered).
- The watcher claim reply fills `mission_info` (field 2 in 7.2); official's reply has none.
- The settle timer is armed again when it fires before the finish; official deactivates.
- An empty level range matches any level. Official fails the config load on one; no 7.2 row
  has one.
- `GetReunionPrivilegeInfoReq` is not handled: its 7.2 cmd id is not in the dump.
- The activation login also sends `ReunionDailyRefreshNotify` after the activate notify, as the
  daily refresh event runs after the login hook; official's order is not checked.

What 7.2 does not receive: v72's `ReunionPrivilegeInfo` is empty (open question 2), so the
privilege's id and counts never reach the client, in the brief or in
`ReunionPrivilegeChangeNotify` (504). The brief's `privilege_id`, `sign_in_has_reward`,
`mission_has_reward`, `first_gift_*` and `first_day_start_time` are not mapped in v72 either.

### V2 watchers

`ReunionV2WatcherExcelConfigData` (134 rows) and
`ReunionV2ScheduleExcelConfigData` (one row) are loaded under `ReunionTables::v2_watchers` and
`v2_schedules`. The reunion feature owns `WatcherKind::ReunionV2` the way it owns the 3.4 mission
watchers: while a reunion runs, the login (fresh or transfer) and the activation add the V2
schedule's watchers next to the mission's, and the settle deletes every V2 watcher the player
holds (`delete_kind`), so a group a later pack no longer names goes too. The watcher engine then
steps them by trigger type like any other owner's, so the explore percent kinds (069) and
`FINISH_CHAPTER` move them. Nothing is saved for them beyond the engine's own progress and the
ids the gift tasks counted: the set is the schedule's group, which a 3.4-style level range does
not narrow.

Agent picks, built on 3.4's reunion watcher handling where 7.2's V2 rules are unknown:

- The scrambled `EHALPDHMKBF` is the watcher group: every V2 watcher row holds 10001 or 10002,
  and it is the only column the V2 schedule row shares with the watcher table (10002). The live set is the only V2 schedule's
  group, as 3.4's single schedule names its mission's group; several schedules mean none.
  Group 10002 (locales from Chenyu Vale on, then Natlan onward, six goals each, unlock then 10%
  to 50%; Archon chapters from 1500) is added; group 10001 (Fontaine, Chenyu Vale and Nostoi
  locales, three goals each; Archon chapters 1001 to 1406) is not.
- V2 watchers have no level range or disuse flag, so the whole group is added at any level.
- A finished V2 watcher sends nothing and is not claimable: the 7.2 V2 notify and claim
  messages are unrecovered (open question 2).
- The settle deletes every V2 watcher's progress, as official `internalDeactivateReunion` does
  for the mission's.
- A goal the player already met finishes as it is added, the way every watcher does on add
  (QST-139), so locale and chapter goals met before the activation count toward the gift tasks
  at once (open question 4).
- Of the group's trigger kinds, `BEYOND_FINISH_PLAY_CNT_REACH` is a leaf nothing reports yet
  (061, QST-145), so its watchers are held but never move.

### Reunion Gifts

`ReunionV2WPWatcherExcelConfigData` (five tasks) and `ReunionV2WPRewardExcelConfigData` (the 250,
500, 750 and 1000 EXP breakpoints) are loaded under `ReunionTables::v2_gift_watchers` and
`v2_gift_rewards`; the V2 area, quest, role and Beyond tables under `v2_areas`, `v2_quests`,
`v2_roles` and `v2_beyond` (id and watcher list, the role's avatar), which only the page reads.
Every one is optional: a pack without them unlocks no gifts. The task columns, as the Fandom
wiki's 7.2 task list reads them: `BPCMOBOHJFH` the EXP per completion (40 per 100 Original Resin,
60, 30, 40), `JNGEIPJHNGD` the completions allowed (resin's "Max 1400" is 14 of 100, the
locales' 0/18, the characters' 0/6), `MJIIOCBMNCH` the task group, which the V2 schedule row
also holds; the breakpoint rows' `PMKOMMIJFBD` group is the schedule's other column.

The reunion feature owns `WatcherKind::ReunionV2Gift`. At an activation the gifts unlock when the
player is at `CONST_VALUE_REUNION_WP_PARAM`'s level (30), has been away its days (45) and its
cooldown (60 days) has passed since the last gifts unlocked, the order and wording the wiki's
eligibility gives; `Reunion::last_gift_activate` keeps that time past the settle. While the
reunion runs, the login and the activation add the schedule's tasks before the V2 watchers, and
the settle deletes them (`delete_kind`). A task's watcher holds its whole run, `progress` times
the completions allowed, so the resin task's target is 1400; the EXP is the completions so far
times the row's EXP.

Agent picks, as no official server has the gifts:

- The 3.4 activation's own checks with the gifts' params (`gifts_eligible`): the previous login
  stands in for the last logout, as for the reunion.
- `TRIGGER_CONSUME_RESIN` is a recovered server kind on items lost (player-watcher): every
  Original Resin paid; condensed resin is another item and does not count. The route is in every
  build, so it also moves the battle pass's two resin missions, 72004 and 73006, which had no
  route before (064, FEA-399).
- `TRIGGER_REUNION_FINISH_WATCHER`'s param is the V2 watcher type's code (`AREA` 1, `QUEST` 2,
  `AVATAR` 3, `BEYOND` 4, the 7.x client enum), the same order as the tasks' jump types. A V2
  watcher's first finish while the reunion runs reports it once (`Active::v2_finish_report`);
  `Active::v2_finished` keeps the counted ids, since a finished watcher fires again when a login
  re-adds it.
- The schedule's `FPPOPKMBDGK` (`[15, 16, 17]`) names the V2 area rows the page lists, as the
  locale task's 18 completions are those three rows' six goals each. Only an area watcher those
  rows list counts toward it (`gift_finish_code`); every group 10002 area watcher stays held, as
  the only rows of several explore and unlock kinds (QST-145).
- A task's progress and its claims reach the client as "Reunion Gifts claims" below says.
- A reunion activated by a build without the gifts keeps them off for its whole run; the next
  activation decides again.
- Rolling back to a build without `WatcherKind::ReunionV2Gift` fails to load a watcher save that
  holds a gift task, as for any watcher kind an older build lacks.

### Reunion Gifts

Read statically from the 7.2 client's reunion module and gifts page (12-02-2026). The gifts info
(`FHOEEHMDHGC`) is the brief's field 955, the notify's 2 and the claims reply's 6:

| Field | Type | Client use |
|---|---|---|
| 2 | uint32 | not traced |
| 4 | uint32 | the score: a breakpoint row is reached when its `score` is at most this |
| 6, 12 | repeated `{1 uint32, 2 uint32}` | not traced |
| 7 | uint32 | the group: the page lists the `ReunionV2WPReward` rows whose group column (`PMKOMMIJFBD`) equals it |
| 8 | repeated `ReunionWatcherInfo` | the tasks, looked up by `watcher_id` (6) |
| 10 | bool | activated: false hides the rows and refuses every claim on the page |
| 11 | repeated uint32 | the taken breakpoint row ids |

The page offers a breakpoint when field 10 is set, the row's score is at most field 4 and its id
is not in field 11; one claim sends that row's id in 3350, "claim all" every such id in one 3350.
A task's button sends 28556 with one id, which the module's own gifts task lookup by
`watcher_id` also takes (agent reading: the task's watcher id). The reply 6777 replaces the
brief's gifts info on retcode 0; 9002 only refreshes the page and any other retcode toasts. 7964
replaces it unprompted. 6777 is the only reply the module reads with the gifts info in it, so
both claims are taken to share it (agent reading).

Mapped on v72 under Open Shen names (`names.toml`, all guessed): `ReunionGiftsInfo` (`cur_score`
4, `reward_group_id` 7, `watcher_list` 8, `is_activated` 10, `taken_reward_id_list` 11; 2, 6 and 12
unmapped and unverified), `ReunionBriefInfo.gifts_info` 955, `TakeReunionGiftsWatcherReq`,
`TakeReunionGiftsRewardReq`, `TakeReunionGiftsRsp`, `ReunionGiftsNotify` and the sign-in claim
of every day, `TakeAllReunionSignInRewardReq` / `Rsp`.

### Reunion Gifts claims

Built as official 3.4 runs the mission watchers and breakpoints, with the gifts' rows:

- `record.rs`: `Active::gift_claims` (`GiftClaims`: the completions claimed per task, the EXP,
  the taken breakpoint row ids), saved in `ActiveBin.gift_claims`. `claim_gift_task` (3.4
  `takeMissionWatcherReward`): gifts off 9002, a task outside the schedule's group or a row with
  no step (`progress` 0) `NOT_FOUND_CONFIG`, every completion claimed 9005, none new since the
  last claim 9006, else the new completions times the row's EXP join the score. `gift_rewards`
  then `take_gift_rewards` (3.4 `takeMissionReward`, one row per id): gifts off 9002, no id
  `FAIL`, a row outside the schedule's breakpoint group `NOT_FOUND_CONFIG`, a taken or repeated
  id 9007, a score below the row's 9008; any refusal refuses the whole claim.
  `sign_in_rewards_all`: each day as `sign_in_rewards`, a repeated day 9004, no day `FAIL`.
- `handlers.rs`: `gifts_info` (`None` while the gifts are off): the EXP, the schedule's
  breakpoint group, one `ReunionWatcherInfo` per task (`cur_progress` the watcher's, capped at
  `total_progress`, the task's whole run; `is_taken_reward` once every completion is claimed),
  `is_activated`, the taken rows. It fills the brief's 955. 28556 and 3350 answer on 6777 with
  the gifts info on success; the breakpoints pay under `ACTION_REASON_REUNION_WP_REWARD` (1193,
  the 7.2 dump's reason). Each gift task completion while the reunion runs sends 7964 once,
  from the login burst on (`GiftsHeard`, seeded there); the login's own watcher steps send none.
  6352 claims its days at once and answers on 7064 with the sign-in info.

Agent picks:

- A task's EXP is paid by its claim, as a 3.4 watcher's score is, not as it finishes; a claim
  takes every completion since the last one.
- The gift claims share the 3.4 reunion retcodes (9002, 9005 to 9008); the 7.2 ones are
  unrecovered.
- Both claims refuse whole: one bad breakpoint or day pays nothing.
- 7064 as 6352's reply is a pairing by shape (084 "Messages").

Unit tests: `record.rs` (the task claim, the breakpoint claim, the sign-in of every day),
`config.rs` (a task's completions), `handlers.rs` (7964 once per completion) and the save part.
The notify, the replies and the brief field are in-game checks.

### Pack row fix

The 7.2 client's schedule row 1005 has its sign-in and mission ids swapped against official
3.4 (official: `dailySignInId` 3, `reunionMissionId` 5). Mission 3's watcher group cannot reach
the 200 and 400 breakpoints at any level. The pack fixes the row to official 3.4's values; the
code reads the row as it is, with no overlay. `the_real_packs_schedule_mission_can_reach_its_last_breakpoint`
(run with `OPEN_SHEN_TEST_PACK`) passes on the live pack, which carries the fix.

## In-game checks

Recorded under FUT-13 in `docs/CATALOGUE.md`; every one carries `client recovery` (open
question 1) until a run shows the 7.2 page reads the 3.4 set. Run them with the server built
with the `feature-reunion` cargo feature; it returns to `all-logic` once they pass.

## Open questions

1. Which table set the 7.2 Reunion page reads (3.4 or V2), and the V2 schedule's columns.
   Partly answered (12-06-2026, "Tables"): the icon opens the V2 page, the 3.4 page opens
   only from the events overview's reunion entry. Still open: the brief fields the V2 page
   reads, the V2 schedule's columns, and whether the events entry shows for our activation.
   Assumed until then: the 3.4 set, the one official 3.4's server reads.
2. The 7.2 request ids of `TakeReunionFirstGiftRewardReq`, `GetReunionPrivilegeInfoReq`, the
   video claim and the 29902 request; the 7.2 field numbers of `ReunionPrivilegeInfo` and the brief's new fields
   other than the gifts info. The gifts claims, reply, notify and info are recovered ("Reunion Gifts", 12-02-2026).
   Assumed: none sent; the first gift, video and banner are not built. The gifts are built
   ("Reunion Gifts claims").
3. The order of `CONST_VALUE_REUNION_PARAM`'s two 14s. Assumed: lost time, then duration.
4. Whether official counts V2 goals met before the activation toward the Reunion Gifts.
   Assumed: yes, as an already met watcher finishes when added. Server-only data of an activation on
   an account that has explored the three locales would settle it.

## Progress

- [11-30-2026] (14:00:00) Recovery from the dump, the live pack and official 3.4 (above); design
  written; the 3.4 tables loaded in `open-shen-resources` (`ReunionTables` under
  `ActivityTables::reunion`).
- [11-30-2026] (11:20:00) Built: `open-shen-feature-reunion` (plugin, handlers, save part),
  wired into the game's stock plugins; FUT-13 and its in-game checks recorded in the catalogue
  and the checklist.
- [11-30-2026] (11:21:10) Review fixes: the login's activate and settle notifies move to the
  burst (rank 4500), a relogin only resends the activate notify (`ReunionReads` from the seam),
  `GetReunionPrivilegeInfoReq` is dropped (no 7.2 req id), the settle timer re-arms, the watcher
  claim reply carries the mission info, unchanged steps are not written back, the reward ids are
  `RewardId`, the crate is out of `all-logic`, and schedule 1005's swapped ids go to the pack.
- [11-30-2026] (16:10:00) DUN-96 and WLD-397, built on the assumed answer to open question 1
  (the 3.4 privilege row): the statue and blossom chest claims with `resin_cost_type` 3 check
  the privilege before the cost through world-gadget's `ReunionPrivilegeRead`, price one claim of
  the row's original resin for two rolls (official 3.4 `StatueComp` and `BlossomChestComp`) and
  spend the use with `ReunionPrivilegeChangeNotify` after the grant. Official's double limit
  (`checkDropBonus` for bonus source 1) is not built: the privilege's daily count (3) keeps a
  day's extra rolls below twice either cap. Whether the 7.2 page offers the claim at all stays
  client recovery on the in-game checks.
- [12-01-2026] `feat/player-avatar-focus-anim-projector` (FEA-371): `ReunionBriefInfoReq` (4610)
  is answered on 20945 in every build by the seam's fallback, as `reunion_brief.rs` above says,
  so builds without `feature-reunion` no longer leave the Paimon menu's request unanswered. Tests
  seen failing on a `todo!()` stub: game `the_stock_build_answers_the_brief_as_not_activated`;
  `a_plugin_answering_the_brief_wins_over_the_fallback` pins the precedence. In-game check under
  FEA-371, not run.
- [12-01-2026] (13:40:00) `feat/feature-reunion-v2-watchers`: the V2 schedule and watcher
  tables loaded, and `WatcherKind::ReunionV2` owned by this crate ("V2 watchers"; agent picks
  listed there). Built on the assumed answer to open question 1 for everything else. Tests seen
  failing first (`v2_watcher_set` on `todo!()`, the row tests before the scrambled keys were
  read). In-game checks under FUT-13 and QST-145, not run.
- [12-01-2026] Review fixes on `feat/feature-reunion-v2-watchers`: the V2 group descriptions
  follow the pack's own area and chapter rows, the schedule's shared group column is the only
  evidence named, and the settle drops every `ReunionV2` watcher the player holds through
  player-watcher's new `delete_kind` (test seen failing first on `todo!()`). The V2 watcher row
  no longer refuses unknown columns, like the other client excel rows.
- [12-02-2026] (22:20:00) `docs/client-recovery-r103`: the Reunion Gifts messages read from the
  7.2 client ("Reunion Gifts", the messages table; open question 2 narrowed to the first gift,
  privilege info, video and 29902). The 7.2 sign-in page also sends 6352 for every claimable day at
  once. Nothing built; FUT-13's blocker reworded.
- [12-03-2026] (02:40:00) `feat/feature-reunion-v2-watcher`: the Reunion Gifts ("Reunion Gifts"
  above; agent picks listed there) and the V2 area, quest, role and Beyond tables, built on the
  assumed answer to open question 1 for the rest. Tests seen failing first on `todo!()` stubs
  (`GiftRules::from_consts`, `gift_watcher_set`, `gift_target`, `gifts_eligible`,
  player-watcher's `consume_resin`) and the row tests before the scrambled keys were read;
  `v2_watcher_type_code` and `first_v2_finish` were stubbed too but their tests were not run
  before the code. In-game check under FUT-13, not run.
- [12-03-2026] (03:30:00) Review fixes on `feat/feature-reunion-v2-watcher`: only the area
  watchers of the schedule's three locales (`FPPOPKMBDGK`) count toward the locale gift task, not
  the whole group's 72; the V2 finish wiring moved into
  `Active::v2_finish_report` with its own tests; the gift breakpoint pack test now fails on
  swapped score and count columns or an uncounted locale filter. Tests seen failing first on
  `todo!()` stubs (`gift_finish_code`, `Active::v2_finish_report`) and the locale row test before
  its key was read. New in-game check under FEA-399 for the battle pass resin missions, not run.
- [12-03-2026] (06:30:00) `feat/feature-reunion-gifts-messages`: the Reunion Gifts messages
  mapped on v72 (28556, 3350, 6777, 7964, the brief's 955) with the sign-in claim of every day
  (6352, 7064 by shape), and their claims, notify and brief field built ("Reunion Gifts claims";
  agent picks listed there), on the assumed answer to open question 1 for the rest. Tests seen
  failing first on `todo!()` stubs (`sign_in_rewards_all`, `claim_gift_task`, `gift_rewards`,
  `take_gift_rewards`) and the save part before `GiftClaimsBin` was written. In-game checks under
  FUT-13, not run.
- [12-03-2026] (07:00:00) Review fixes on `feat/feature-reunion-gifts-messages`: a gift task row
  with no step is refused (`NOT_FOUND_CONFIG`) instead of paying every completion, 7964 goes once
  per completion from the login burst on (`gift_completions`, `GiftsHeard`), and the unmapped
  gifts info, 6777 and 7064 fields are called unverified. The 7.2 dump names none of them, so
  they stay unmapped. Tests seen failing first on `todo!()` stubs (`gift_completions`,
  `GiftsHeard::advance`) and on the stepless task row. New in-game check under FUT-13 for a
  partial task claim, not run.
- [12-06-2026] `docs/client-recovery-12-06-2`: open question 1 narrowed from the 7.2 client
  ("Tables"): the reunion icon opens the V2 page, the 3.4 page only the events overview's
  reunion entry. FUT-13, DUN-96 and WLD-397's waiting lines name what is still open. Nothing
  built.
