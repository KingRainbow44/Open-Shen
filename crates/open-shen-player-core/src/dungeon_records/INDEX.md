# Index of `dungeon_records/`

The `player-core/dungeon-records` part: the dungeons a player passed, today's successes, the
weekly boss resin discount, the boss chest takes and the entrances with a Quick Challenge on.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `boss_chest.rs`: `boss_chest_takes` and `count_boss_chest_take` (official `PlayerSceneComp`'s
  `refreshAndGetBossChestTakeNum` and `addBossChestTakeNum`): an open-world boss chest's takes this
  week, per scene restarted once its last take is in an earlier week, the all-time total and
  `BossChestTaken`; `dungeon_boss_chest_full` and `count_dungeon_boss_chest_take` (official
  `PlayerDungeonComp`'s): a dungeon's takes per `DungeonSerialConfigData` serial against its
  `maxTakeNum`, restarted in a new week, full without a serial row; for the game seam's boss chest
  claim.
- `entry.rs`: `entry_info` (official `fillDungeonEntryInfo`): each dungeon's id and pass, and on a
  `DUNGEON_BOSS` row with a serial row the weekly refresh time and a weekly boss's discount info,
  for the game seam's `DungeonEntryInfoReq`.
- `mod.rs`: `DungeonRecords`, `WeeklyBoss`, `BossChestTakes`, `SceneBossChests`,
  `SerialBossChest`, `check_enter` (official `enterDungeon`'s player
  side: the row and `limitLevel`), `can_multi_enter` (official `isCanMulEnter`, the row's
  `involveType`, a dynamic one once passed, for 071's matching), `settle` (official `onDungeonSucceed`: a success counts for
  the day, a single-player first pass grants the row's first pass reward (its server `firstPassRewardId`,
  else the client preview) through `grant_or_mail`,
  then `DungeonFinished` with the run's mode), `DungeonOutcome`, `RunMode`, `FirstPass`, `SettleRewards`; a daily
  refresh clears the day's successes.
- `persist.rs`: `DUNGEON_RECORDS`, the `player-core/dungeon-records` entry.
- `roster.rs`: `roster_dungeons` (official `getDungeonSetByRosterID`): a roster's pool for a
  time, the open time read in `DailyRules`' zone, for 053's `GetOpeningDungeonListByRosterId`.
- `weekly_boss.rs`: `WeeklyBossRules` (`CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM` and the
  `DUNGEON_ENTRY_TYPE_TRIAL` entries' dungeons), `is_weekly_boss_chest`, `weekly_boss_cost`
  (`ceil(original * ratio)` for the week's first claims), `count_weekly_discount`, the entry
  panel's and boss chests' `discount_info` and `next_week_start`, and `week_day` (official
  `getTimeWeekDay`, which picks an entrance's daily domains); weeks start on Monday at the daily
  reset hour.
