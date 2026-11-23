# Index of `open-shen-feature-tower/`

The Spiral Abyss, player side (plan 070): which schedule is current, floor records and stars,
the monthly rollover, team select, level entry, buffs and settle, floor star chests and the
record handbook.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_tower`.
- `proto/save.proto`: Save messages `TowerCompBin`, `FloorRecordBin`, `MonthlySummaryBin`,
  `FightSummaryBin`, `FightStatisticBin`, `TowerProgressBin`, `TeamBin`, `TowerBuffListBin` (the
  daily offers), `AvatarStateBin`; pinned by `proto/schema.lock`.
- `src/handlers.rs`: `TowerAllDataReq` (refresh, first interact, the next enterable floor's
  record, floor open times, monthly briefs), `TowerRecordHandbookReq`, `TowerBriefDataNotify`
  (the login burst at rank 2600), `TowerFloorRecordChangeNotify`, `TowerCurLevelRecordChangeNotify`.
  - [ ] **In-game:** open the Spiral Abyss menu at the teleporter; the current period, its end
    date and the floors 9 to 12 lineup show, matching the 7.2 schedule for today.
  - [ ] **In-game:** with a finished period in the save, open the Abyss record handbook; the
    period shows with its best floor, chamber and stars, and the running period does not.
- `src/lib.rs`: `PLUGIN` (`feature-tower`), `OPEN_STATE` (42, no 7.2 row, so always open), the
  ids `TowerScheduleId`, `TowerFloorId`, `TowerBuffId` and `StarMask`; the tower opening and
  `DailyRefresh` run `record::check_and_refresh`.
- `src/mirror.rs`: Official mirror avatars as state on the real avatars: `AvatarState` (HP and
  energy as fractions, alive at 0.01 HP), `OverworldAvatars` (the real values kept while a level
  holds the avatars), `level_start` (each team avatar full unless carried).
  - [ ] **In-game:** hurt the team in the overworld, pick it for a floor and enter chamber 1;
    every avatar starts at full HP and full energy.
  - [ ] **In-game:** take damage in chamber 1 and pass it, then continue to chamber 2; the HP and
    energy left at the end of chamber 1 carry over. Fail chamber 2 and retry; it starts again
    from those values.
  - [ ] **In-game:** leave the Abyss after a chamber; the overworld team shows the HP and energy
    it had before entering.
- `src/persist.rs`: The `feature-tower/tower` save part, the daily offers and `OverworldAvatars`
  included; a run saved inside a level loads with its teams chosen.
- `src/progress.rs`: `TowerProgress` (official `cur_level_record` with the mirror values, plus
  the saved `reset_pending` and the runtime attempt and level pick) and `RunState`; the intents
  `SelectTowerBuff`, `SurrenderTowerLevel`; `enter_level`, the `TowerEnterLevelReq` checks the
  seam answers with (one weighted offer per buff list, kept per level id for the day, the
  `EnterTowerLevel` it runs, with the level row's monster level), `TowerBuffSelectReq`,
  `TowerSurrenderReq` and `on_enter_failed` for 050's `TowerEnterFailed` (back to the level still
  live, else to the chosen teams).
  - [x] **In-game:** pick teams for a floor and enter chamber 1; the chamber loads with the first
    team and the blessing choice shows the offered blessings.
  - [ ] **In-game:** pick a blessing in a chamber; it applies to the team, and picking again is
    refused.
  - [ ] **In-game:** pick a blessing in a chamber, fail it and retry; the retry offers the
    blessing choice again and the old pick is not on the team.
  - [x] **In-game:** surrender inside a chamber; the run ends and the Abyss menu shows no run in
    progress.
  - [ ] **In-game:** enter chamber 1 of a floor and note the blessings offered; surrender, pick
    the teams again, relog and enter chamber 1 again; the same blessings show. After the daily
    reset (admin-set clock) and reopening the Abyss menu, chamber 1 rolls a new offer.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/record.rs`: `TowerRecords` (with `entrance_stars`), `FloorRecord`, `MonthlySummary`,
  `FightSummary`, `FightStatistic` (official `TowerFightStatistic`: reveals, the level sums
  `merge` adds, `summarize` into the summary's pairs), `DailyOffers`
  (official `daily_level_buff_map`) with `daily_offers_due` and `check_and_refresh` (the day's
  offers cleared outside a level, then the schedule), `refresh_schedule` (rollover: schedule
  floors cleared, entrance floors kept, 12 summaries),
  `reset_stale_run` (a run on a schedule floor a rollover marked pending, reset once out of its
  level; runs on entrance floors are kept) and the wall timer at `schedule::next_change`.
  - [ ] **In-game:** with records from the previous period (admin-set clock), log in after the
    rollover; floors 9 to 12 are empty and floors 1 to 8 keep their stars.
  - [ ] **In-game:** pick teams for floor 10 and leave before the rollover (admin-set clock), then
    log in after it; the Abyss menu shows no run in progress. Do the same on floor 5; its picked
    teams are still there.
- `src/reward.rs`: `star_reward`, `chamber_reward` (reward group row first, then the floor or
  level row), `TowerGetFloorStarRewardReq` claiming every reached chest at once, progress kept as
  the official chest index 1 to 3.
  - [x] **In-game:** with three stars on a floor, open the floor reward chest; the reward arrives
    and the chest shows claimed after a relog.
  - [x] **In-game:** claim the 3-star chest, then reach six stars on the same floor and relog;
    the 3-star chest shows claimed, the 6-star chest is claimable, and claiming it grants only
    the 6-star reward.
- `src/schedule.rs`: `current` (override window first, then the highest excel id open),
  `next_change`, `entrance`, `lineup`, `check_floor_enterable` (official order and retcodes),
  `is_finished_entrance_floor`.
  - [ ] **In-game:** with six stars on floor 8 from chambers 1 and 2 only, open the Abyss menu;
    floor 9 stays locked. Pass chamber 3; floor 9 opens.
- `src/settle.rs`: `TowerSettle`, `LevelOutcome` and `on_dungeon_settled` (official
  `onDungeonSettle`): stars joined per level, the first pass reward granted or mailed, the next
  level with the team's values carried or the next floor's record, the summary's best floor and
  stars, past the entrance the team avatars' reveals, the level's fight merged and the summary's
  combat pairs, the `watchers.rs` reports, the end notify the seam puts in `DungeonSettleNotify`; a stale attempt
  changes nothing.
  - [x] **In-game:** clear a chamber with three stars; the end screen lists the first-clear
    reward and the floor shows three stars afterwards. Clear it again; no second first-clear
    reward.
  - [x] **In-game:** clear chamber 3 of a floor with six stars or more; the end screen offers
    the next floor, and the Abyss menu shows it open.
  - [ ] **In-game:** fail a chamber by letting the timer run out; the failure screen shows and the
    chamber can be entered again with the same teams.
- `src/team.rs`: `order_teams`, `check_teams` and `TowerTeamSelectReq` (3 second throttle,
  `IS_IN_DUNGEON` while a level runs, run restarted at level 1).
  - [ ] **In-game:** pick two teams for floor 9; the selection is accepted. Picking the same
    character in both teams is refused by the client or the server.
- `src/testing.rs`: Test-only tower tables (levels with dungeons, monster levels and buff
  offers, the three buff lastings) and `Harness` over a hand-built pack, capturing the intents.
- `src/watchers.rs`: A level pass to player-watcher (`TOWER_STARS_NUM` with the stars it added,
  `DONE_TOWER_STARS` with the entrance stars and its refresh on add, `FINISH_TOWER_LEVEL` by
  floor and level index, `DONE_TOWER_UNHURT` on a pass 050 did not mark hurt,
  `DONE_TOWER_GADGET_UNHURT` by floor, level and a gadget not hurt in the level) and to
  player-quest (`QuestTrigger::FinishTowerLevel`).
  - [ ] **In-game:** on an account with no Abyss stars, `tp 1639 197 -2660 3`, pick a team for
    floor 1 and clear chamber 1 with three stars (`killall all` per wave); the achievements menu
    shows achievement 82051 (72 corridor stars) at 3 of 72, and still after `relog`.
  - [ ] **In-game:** clear floors 1 to 3, then chamber 3 of floor 4; achievement 82044 shows as
    complete in the achievements menu.
  - [ ] **In-game:** clear floor 2 chamber 3 without any avatar taking damage; achievement 82047
    shows as complete. Clear it again after taking a hit on an account without it; it stays
    open.
  - [ ] **In-game:** clear floor 2 chamber 2 with the guarded gadget never hit; achievement 82050
    shows as complete.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: no 7.2 tower open state
  row, schedule 125 current on 2026-11-19 with its four spire floors and every star chest.
