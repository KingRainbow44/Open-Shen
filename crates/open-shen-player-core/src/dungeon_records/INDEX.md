# Index of `dungeon_records/`

The `player-core/dungeon-records` part: the dungeons a player passed, today's successes and the
weekly boss resin discount.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `entry.rs`: `entry_info` (official `fillDungeonEntryInfo`): each dungeon's id and pass, and on a
  `DUNGEON_BOSS` row with a serial row the weekly refresh time and a weekly boss's discount info,
  for the game seam's `DungeonEntryInfoReq`.
- `mod.rs`: `DungeonRecords`, `WeeklyBoss`, `check_enter` (official `enterDungeon`'s player
  side: the row and `limitLevel`), `can_multi_enter` (official `isCanMulEnter`, the row's
  `involveType`, a dynamic one once passed, for 071's matching), `settle` (official `onDungeonSucceed`: a success counts for
  the day, a single-player first pass grants the row's first pass reward through `grant_or_mail`,
  then `DungeonFinished` with the run's mode), `DungeonOutcome`, `RunMode`, `FirstPass`, `SettleRewards`; a daily
  refresh clears the day's successes.
  - [ ] **In-game:** blocked until a pack has the first pass reward rows (none of the 36 7.2
    dungeon rows' `firstPassRewardPreviewID` is in `RewardExcelConfigData`): clear a domain for
    the first time alone; the first clear reward shows, and clearing it again grants no first
    clear reward, also after a relog.
- `persist.rs`: `DUNGEON_RECORDS`, the `player-core/dungeon-records` entry.
- `roster.rs`: `roster_dungeons` (official `getDungeonSetByRosterID`): a roster's pool for a
  time, the open time read in `DailyRules`' zone, for 053's `GetOpeningDungeonListByRosterId`.
- `weekly_boss.rs`: `WeeklyBossRules` (`CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM` and the
  `DUNGEON_ENTRY_TYPE_TRIAL` entries' dungeons), `is_weekly_boss_chest`, `weekly_boss_cost`
  (`ceil(original * ratio)` for the week's first claims), `count_weekly_discount`, the entry
  panel's `discount_info` and `next_week_start`, and `week_day` (official `getTimeWeekDay`, which
  picks an entrance's daily domains); weeks start on Monday at the daily reset hour.
  - [ ] **In-game:** blocked on boss chests opening (world-gadget refuses every chest that is not
    `ChestKind::Common`): claim a weekly boss reward three times in one week; each costs 30
    resin, the fourth 60.
