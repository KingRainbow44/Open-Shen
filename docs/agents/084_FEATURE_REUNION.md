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
  1005: level 10, sign-in group 5, mission 3, privilege 1, first gift 3006300), `ReunionSignIn`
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
EXP, locales, the Homeward Path quests, the video). Which set the 7.2 page reads, and how the V2
schedule's obfuscated columns map, is client recovery: without the client's table readers the
V2 set cannot be wired. This round builds on the 3.4 set (open question 1).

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
| 8481 / 29513 | `GetReunionPrivilegeInfoReq` / `Rsp` | rsp mapped; AstaPS names 8481 the req |
| ? / 26008 | `TakeReunionFirstGiftRewardReq` / `Rsp` | rsp mapped, req id unrecovered |
| ? / 23774 | `TakeReunionVideoRewardRsp` (`LAHGBMAKKOG`) | new: video info at 1, retcode 13 |
| ? / 6777 | `PKEFEAJJNDO`: two uint32 lists, the gifts info at 6, retcode 10 | new, unnamed |
| 7964 | `POFNEIOFPLI`: the gifts info at 2 | new notify, unnamed |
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

`crates/open-shen-feature-reunion`, plugin `feature-reunion`, no burst rank (official sends
nothing at login unless it activates, or `ReunionActivateNotify` on a relogin).

- `config.rs`: `Rules { cd_days, lost_days, last_days }` from `CONST_VALUE_REUNION_PARAM`;
  `current_schedule` (official `findCurVersionReunionScheduleConfig`: the only row, none when
  there are several); `PrivilegeKind { Dungeon, Blossom }` with the table names;
  `level_in_range` (official `isLevelInWatcherLevelRange`); `watcher_set` (a group's live rows
  in the player's level range).
- `record.rs`: the `Reunion` component, `last_activate` plus `Option<Active>`, and the pure
  official steps: `eligible`, `Active::start`, `is_finished`, `auto_sign_in`,
  `refresh_privilege`, `remaining_privilege`, `privilege_matches`, `use_privilege`,
  `open_day_start` (official `getBeginTimeByOpenDay`), `claim_sign_in`, `claim_watcher`,
  `claim_mission`, `has_sign_in_reward`, `has_mission_reward`, `watcher_finished`.
- `handlers.rs`: login (deactivate a finished one with `ReunionSettleNotify`, try to activate
  with `ReunionActivateNotify`, re-add the mission watchers, sign in, refresh the privilege,
  start the settle timer; a relogin resends the activate notify), the daily refresh
  (`ReunionDailyRefreshNotify`), the settle timer, `WatcherProgressed` for `Reunion` watchers
  (`UpdateReunionWatcherNotify`), and the seven request handlers.
- `persist.rs`: the `feature-reunion/reunion` save part, official `ReunionRecordBin` fields.
- `lib.rs`: `privilege_valid` and `use_privilege` for DUN-96's statue and blossom claims.

Unit tests cover `record.rs` and `config.rs` (eligibility, sign-in, claims, privilege counts,
open days, level ranges) and the save part. Handlers and notifies are in-game checks.

Deviations, each documented where it lives:

- Official counts the absence from the last logout; Open Shen keeps no logout time, so the
  previous login's start stands in (`LoginTimes::last`). An absence that began with a long
  session counts a day or so long.
- Official's feature switch "closed with mark" is not built (no feature switches).
- `version` is `"7.2"` (official sends its own version string; the 7.2 value is unrecovered).

## In-game checks

Recorded under FUT-13 in `docs/CATALOGUE.md`; every one carries `client recovery` (open
question 1) until a run shows the 7.2 page reads the 3.4 set.

## Open questions

1. Which table set the 7.2 Reunion page reads (3.4 or V2), and the V2 schedule's columns.
   Assumed: the 3.4 set, the one official 3.4's server reads. Needs the client's table readers.
2. The 7.2 request ids of `TakeReunionFirstGiftRewardReq`, the video and gifts claims and the
   29902 request; the 7.2 field numbers of `ReunionPrivilegeInfo` and the brief's new fields.
   Assumed: none sent; the first gift, video, gifts and banner are not built.
3. The order of `CONST_VALUE_REUNION_PARAM`'s two 14s. Assumed: lost time, then duration.

## Progress

- [11-30-2026] (14:00:00) Recovery from the dump, the live pack and official 3.4 (above); design
  written; the 3.4 tables loaded in `open-shen-resources` (`ReunionTables` under
  `ActivityTables::reunion`).
