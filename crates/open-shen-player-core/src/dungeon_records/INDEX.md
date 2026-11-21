# Index of `dungeon_records/`

The `player-core/dungeon-records` part: the dungeons a player passed, today's successes and the
weekly boss resin discount.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `mod.rs`: `DungeonRecords`, `WeeklyBoss`, `check_enter` (official `enterDungeon`'s player
  side: the row and `limitLevel`), `settle` (official `onDungeonSucceed`: a success counts for
  the day, a single-player first pass grants the row's first pass reward through `grant_or_mail`,
  then `DungeonFinished`), `DungeonOutcome`, `RunMode`, `FirstPass`, `SettleRewards`; a daily
  refresh clears the day's successes.
  - [ ] **In-game:** clear a domain for the first time alone; the first clear reward shows once,
    and clearing it again grants no first clear reward, also after a relog.
- `persist.rs`: `DUNGEON_RECORDS`, the `player-core/dungeon-records` entry.
- `weekly_boss.rs`: `WeeklyBossRules` (`CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM` and the
  `DUNGEON_ENTRY_TYPE_TRIAL` entries' dungeons), `is_weekly_boss_chest`, `weekly_boss_cost`
  (`ceil(original * ratio)` for the week's first claims), `count_weekly_discount`; weeks start
  on Monday at the daily reset hour.
  - [ ] **In-game:** claim a weekly boss reward three times in one week; each costs 30 resin, the
    fourth 60 (needs 048's boss chest).
