# Index of `dungeon_records/`

The `player-core/dungeon-records` part: the dungeons a player passed, today's successes, the
weekly boss resin discount and the world boss chest takes.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `boss_chest.rs`: `boss_chest_takes` and `count_boss_chest_take` (official `PlayerSceneComp`'s
  `refreshAndGetBossChestTakeNum` and `addBossChestTakeNum`): an open-world boss chest's takes this
  week, per scene restarted once its last take is in an earlier week, the all-time total and
  `BossChestTaken`, for the game seam's boss chest claim.
- `entry.rs`: `entry_info` (official `fillDungeonEntryInfo`): each dungeon's id and pass, and on a
  `DUNGEON_BOSS` row with a serial row the weekly refresh time and a weekly boss's discount info,
  for the game seam's `DungeonEntryInfoReq`.
- `mod.rs`: `DungeonRecords`, `WeeklyBoss`, `BossChestTakes`, `SceneBossChests`, `check_enter` (official `enterDungeon`'s player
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
  panel's and boss chests' `discount_info` and `next_week_start`, and `week_day` (official
  `getTimeWeekDay`, which picks an entrance's daily domains); weeks start on Monday at the daily
  reset hour.
  - [ ] **In-game:** defeat Andrius (scene 3, group 133002259) and claim his chest; 30 of the 60
    resin goes (the week's first discounted claim), and the chest's dialog showed 30.
