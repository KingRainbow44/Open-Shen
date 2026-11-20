# Index of `open-shen-feature-tower/`

The Spiral Abyss, player side (plan 070): which schedule is current, floor records and stars,
the monthly rollover, team select, floor star chests and the record handbook.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_tower`.
- `proto/save.proto`: Save messages `TowerCompBin`, `FloorRecordBin`, `MonthlySummaryBin`,
  `FightSummaryBin`, `TowerProgressBin`, `TeamBin`; pinned by `proto/schema.lock`.
- `src/handlers.rs`: `TowerAllDataReq` (refresh, first interact, the next enterable floor's
  record, floor open times, monthly briefs), `TowerRecordHandbookReq`, `TowerBriefDataNotify`
  (the login burst at rank 2600), `TowerFloorRecordChangeNotify`, `TowerCurLevelRecordChangeNotify`.
  - [ ] **In-game:** open the Spiral Abyss menu at the teleporter; the current period, its end
    date and the floors 9 to 12 lineup show, matching the 7.2 schedule for today.
  - [ ] **In-game:** with a finished period in the save, open the Abyss record handbook; the
    period shows with its best floor, chamber and stars, and the running period does not.
- `src/lib.rs`: `PLUGIN` (`feature-tower`), `OPEN_STATE` (42, no 7.2 row, so always open), the
  ids `TowerScheduleId`, `TowerFloorId`, `TowerBuffId` and `StarMask`.
- `src/persist.rs`: The `feature-tower/tower` save part; a run saved inside a level loads with
  its teams chosen.
- `src/progress.rs`: `TowerProgress` (official `cur_level_record`, plus the saved
  `reset_pending`) and `RunState`.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/record.rs`: `TowerRecords`, `FloorRecord`, `MonthlySummary`, `FightSummary`,
  `refresh_schedule` (rollover: schedule floors cleared, entrance floors kept, 12 summaries),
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
  - [ ] **In-game:** with three stars on a floor, open the floor reward chest; the reward arrives
    and the chest shows claimed after a relog.
  - [ ] **In-game:** claim the 3-star chest, then reach six stars on the same floor and relog;
    the 3-star chest shows claimed, the 6-star chest is claimable, and claiming it grants only
    the 6-star reward.
- `src/schedule.rs`: `current` (override window first, then the highest excel id open),
  `next_change`, `entrance`, `lineup`, `check_floor_enterable` (official order and retcodes),
  `is_finished_entrance_floor`.
  - [ ] **In-game:** with six stars on floor 8 from chambers 1 and 2 only, open the Abyss menu;
    floor 9 stays locked. Pass chamber 3; floor 9 opens.
- `src/team.rs`: `order_teams`, `check_teams` and `TowerTeamSelectReq` (3 second throttle, run
  restarted at level 1).
  - [ ] **In-game:** pick two teams for floor 9; the selection is accepted. Picking the same
    character in both teams is refused by the client or the server.
- `src/testing.rs`: Test-only tower tables and `Harness` over a hand-built pack.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: no 7.2 tower open state
  row, schedule 125 current on 2026-11-19 with its four spire floors and every star chest.
